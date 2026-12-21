use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use bytes::{Buf, Bytes, BytesMut};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use http_body_util::BodyExt;
use thiserror::Error;
use tokio::sync::{Mutex, Notify, watch};
use windm_core::{BucketState, ConnectionInfo, PreallocMode, RateLimiter, SegmentState, format_speed_mbps};
use windm_storage::CoalescedFileWriter;

use crate::transport::{
    ProxyConfig, basic_auth_header, send_h3_request_with_slot, send_hyper_request, send_hyper_request_with_slot,
    try_http3_probe,
};

enum ResponseBody {
    Hyper(hyper::body::Incoming),
    H3(Box<h3::client::RequestStream<h3_quinn::BidiStream<Bytes>, Bytes>>),
}

impl ResponseBody {
    async fn next_chunk(&mut self) -> Result<Option<Bytes>, ()> {
        match self {
            Self::Hyper(body) => loop {
                match body.frame().await {
                    Some(Ok(frame)) => {
                        if let Ok(data) = frame.into_data()
                            && !data.is_empty()
                        {
                            return Ok(Some(data));
                        }
                    }
                    Some(Err(_)) => return Err(()),
                    None => return Ok(None),
                }
            },
            Self::H3(stream) => loop {
                match stream.recv_data().await {
                    Ok(Some(mut chunk)) => {
                        if chunk.has_remaining() {
                            return Ok(Some(chunk.copy_to_bytes(chunk.remaining())));
                        }
                    }
                    Ok(None) => return Ok(None),
                    Err(_) => return Err(()),
                }
            },
        }
    }
}

#[derive(Debug, Error)]
pub enum HttpEngineError {
    #[error("HTTP request failed: {0}")]
    Transport(String),
    #[error("Server returned HTTP status {0}")]
    HttpStatus(u16),
    #[error("Server Range response mismatch: {0}")]
    RangeMismatch(String),
    #[error("HTTP transfer incomplete: received {downloaded} / {total} bytes")]
    Incomplete { downloaded: u64, total: u64 },
    #[error("Disk I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Task paused")]
    Paused,
    #[error("Task cancelled")]
    Cancelled,
}

/// Parse an HTTP `Content-Range: bytes S-E/T` header into `(start, end, total)`.
fn parse_content_range(val: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = val.trim().strip_prefix("bytes ")?;
    let (range_part, total_part) = rest.split_once('/')?;
    let (start_s, end_s) = range_part.trim().split_once('-')?;
    let start = start_s.trim().parse::<u64>().ok()?;
    let end = end_s.trim().parse::<u64>().ok()?;
    if end < start {
        return None;
    }
    let total = match total_part.trim() {
        "*" => None,
        t => Some(t.parse::<u64>().ok()?),
    };
    Some((start, end, total))
}

#[derive(Debug, Clone)]
pub struct HttpDownloadRequest {
    pub task_id: String,
    pub url: String,
    pub final_path: PathBuf,
    pub part_path: PathBuf,
    pub threads: u8,
    pub prealloc: PreallocMode,
    pub write_cache_mb: u32,
    pub use_auth: bool,
    pub auth_user: String,
    pub auth_pass: String,
    pub proxy: ProxyConfig,
    pub existing_segments: Vec<SegmentState>,
    pub existing_total_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct HttpProgressUpdate {
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub down_speed_mbps: f64,
    pub negotiated_proto: String,
    pub total_pieces: u32,
    pub piece_size_label: String,
    pub buckets: Vec<BucketState>,
    pub segments: Vec<SegmentState>,
    pub connections: Vec<ConnectionInfo>,
}

#[derive(Debug, Clone)]
pub struct HttpDownloadOutcome {
    pub total_bytes: u64,
    pub negotiated_proto: String,
}

#[derive(Debug, Clone)]
struct WorkerView {
    id: usize,
    addr: String,
    proto: String,
    speed_bps: u64,
    start: u64,
    end: u64,
    stolen: bool,
    active: bool,
}

struct WorkPool {
    segments: Vec<SegmentState>,
    seg_ends: Vec<Arc<AtomicU64>>,
    seg_downloaded: Vec<Arc<AtomicU64>>,
    assigned: Vec<Option<usize>>, // segment_idx -> worker_id
    workers: Vec<WorkerView>,
    total_bytes: u64,
}

impl WorkPool {
    fn new(segments: Vec<SegmentState>, total_bytes: u64, worker_count: usize) -> Self {
        let n_seg = segments.len();
        let seg_ends = segments.iter().map(|s| Arc::new(AtomicU64::new(s.end))).collect();
        let seg_downloaded = segments
            .iter()
            .map(|s| Arc::new(AtomicU64::new(s.downloaded)))
            .collect();
        let workers = (0..worker_count)
            .map(|i| WorkerView {
                id: i + 1,
                addr: String::new(),
                proto: "HTTP".to_string(),
                speed_bps: 0,
                start: 0,
                end: 0,
                stolen: false,
                active: false,
            })
            .collect();
        Self {
            segments,
            seg_ends,
            seg_downloaded,
            assigned: vec![None; n_seg],
            workers,
            total_bytes,
        }
    }

    fn sync_atomics(&mut self) {
        for (i, seg) in self.segments.iter_mut().enumerate() {
            seg.downloaded = self.seg_downloaded[i].load(Ordering::Relaxed);
        }
    }

    /// Claim an unassigned unfinished segment, or steal half of the largest remaining active segment!
    fn acquire_or_steal(&mut self, worker_idx: usize) -> Option<(usize, bool)> {
        self.sync_atomics();

        // 1. First look for any unassigned unfinished segment
        for (i, seg) in self.segments.iter().enumerate() {
            if !seg.done && self.assigned[i].is_none() {
                self.assigned[i] = Some(worker_idx);
                return Some((i, false));
            }
        }

        // 2. Work-Stealing: find active segment with largest remaining bytes (> 1 MB)
        const MIN_STEAL_REMAINING: u64 = 1024 * 1024;
        let mut best_idx: Option<usize> = None;
        let mut best_rem: u64 = MIN_STEAL_REMAINING;

        for (i, seg) in self.segments.iter().enumerate() {
            if !seg.done && seg.end != u64::MAX {
                let rem = seg.remaining();
                if rem > best_rem {
                    best_rem = rem;
                    best_idx = Some(i);
                }
            }
        }

        let victim_idx = best_idx?;
        let victim = &mut self.segments[victim_idx];
        let cur = victim.current_offset();
        let old_end = victim.end;
        let half = old_end.saturating_sub(cur).div_ceil(2);
        if half < 256 * 1024 {
            return None;
        }
        let steal_start = cur + half;
        victim.end = steal_start - 1;
        self.seg_ends[victim_idx].store(steal_start - 1, Ordering::Release);

        let new_id = self.segments.len();
        self.segments.push(SegmentState {
            id: new_id,
            start: steal_start,
            end: old_end,
            downloaded: 0,
            done: false,
        });
        self.seg_ends.push(Arc::new(AtomicU64::new(old_end)));
        self.seg_downloaded.push(Arc::new(AtomicU64::new(0)));
        self.assigned.push(Some(worker_idx));
        Some((new_id, true))
    }

    fn build_durable_segments(&self, writer: &CoalescedFileWriter) -> Vec<SegmentState> {
        self.segments
            .iter()
            .map(|seg| {
                let dur_len = writer.durable_prefix_len(seg.start, seg.end);
                let dur_done = if seg.end == u64::MAX {
                    seg.done
                } else {
                    let seg_len = seg.end.saturating_sub(seg.start).saturating_add(1);
                    dur_len >= seg_len
                };
                SegmentState {
                    id: seg.id,
                    start: seg.start,
                    end: seg.end,
                    downloaded: dur_len,
                    done: dur_done,
                }
            })
            .collect()
    }

    fn has_in_flight(&self) -> bool {
        self.segments
            .iter()
            .enumerate()
            .any(|(i, s)| !s.done && self.assigned[i].is_some())
    }

    fn total_downloaded(&self) -> u64 {
        self.segments.iter().map(|s| s.downloaded).sum()
    }

    fn build_buckets(&self) -> Vec<BucketState> {
        let slots = if self.segments.len() <= 96 && !self.segments.is_empty() && self.total_bytes == 0 {
            self.segments.len()
        } else if self.segments.len() <= 32 {
            self.segments.len().max(1)
        } else {
            96
        };

        if self.total_bytes == 0 {
            return self
                .segments
                .iter()
                .take(slots)
                .map(|s| {
                    if s.done {
                        BucketState::Done
                    } else if s.downloaded > 0 {
                        BucketState::Writing
                    } else {
                        BucketState::Pending
                    }
                })
                .collect();
        }

        let mut buckets = vec![BucketState::Pending; slots];
        let slot_size = (self.total_bytes as f64 / slots as f64).max(1.0);

        for (slot_idx, bucket) in buckets.iter_mut().enumerate() {
            let s_start = (slot_idx as f64 * slot_size) as u64;
            let s_end = (((slot_idx + 1) as f64 * slot_size) as u64).min(self.total_bytes);
            if s_end <= s_start {
                continue;
            }
            let slot_len = s_end - s_start;
            let mut covered = 0u64;
            let mut has_active = false;

            for (seg_idx, seg) in self.segments.iter().enumerate() {
                let seg_done_end = seg.current_offset().min(seg.end.saturating_add(1));
                let ov_start = s_start.max(seg.start);
                let ov_end = s_end.min(seg_done_end);
                if ov_end > ov_start {
                    covered = covered.saturating_add(ov_end - ov_start);
                }
                if self.assigned[seg_idx].is_some() && !seg.done {
                    let cur = seg.current_offset();
                    if cur >= s_start && cur < s_end {
                        has_active = true;
                    }
                }
            }

            if covered >= slot_len {
                *bucket = BucketState::Done;
            } else if has_active {
                *bucket = BucketState::Writing;
            } else if covered > 0 {
                *bucket = BucketState::Partial;
            } else {
                *bucket = BucketState::Pending;
            }
        }

        buckets
    }

    fn build_connections(&self) -> Vec<ConnectionInfo> {
        self.workers
            .iter()
            .filter(|w| w.active)
            .map(|w| ConnectionInfo {
                id: format!("Worker #{:02}", w.id),
                addr: w.addr.clone(),
                proto: w.proto.clone(),
                speed: format_speed_mbps(w.speed_bps as f64 / (1024.0 * 1024.0)),
                range_or_client: if w.end == u64::MAX {
                    "Stream (No Range)".to_string()
                } else {
                    format!("0x{:X} - 0x{:X}", w.start, w.end)
                },
                state: if w.stolen {
                    "Work-Stealing".to_string()
                } else {
                    "Active".to_string()
                },
            })
            .collect()
    }
}

struct ProbeMeta {
    final_url: String,
    total_bytes: u64,
    accept_ranges: bool,
    proto_label: String,
    h3_supported: bool,
}

async fn probe_url(req: &HttpDownloadRequest) -> Result<ProbeMeta, HttpEngineError> {
    let mut headers = HeaderMap::new();
    if req.use_auth && !req.auth_user.is_empty() {
        headers.insert(
            http::header::AUTHORIZATION,
            basic_auth_header(&req.auth_user, &req.auth_pass),
        );
    }

    let head = send_hyper_request(&req.url, Method::HEAD, &headers, &req.proxy).await;
    let opened = match head {
        Ok(o) if o.response.status().is_success() => o,
        _ => {
            headers.insert(http::header::RANGE, HeaderValue::from_static("bytes=0-0"));
            send_hyper_request(&req.url, Method::GET, &headers, &req.proxy)
                .await
                .map_err(HttpEngineError::Transport)?
        }
    };

    let status = opened.response.status();
    if !status.is_success() && status != StatusCode::PARTIAL_CONTENT {
        return Err(HttpEngineError::HttpStatus(status.as_u16()));
    }

    let resp_headers = opened.response.headers();
    let total_bytes = if status == StatusCode::PARTIAL_CONTENT {
        resp_headers
            .get(http::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range)
            .and_then(|(_, _, total)| total)
            .unwrap_or(0)
    } else {
        resp_headers
            .get(http::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0)
    };

    let accept_ranges = status == StatusCode::PARTIAL_CONTENT
        || resp_headers
            .get(http::header::ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("bytes"));

    let alt_svc_h3 = resp_headers
        .get("alt-svc")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("h3="));

    let h3_supported = if alt_svc_h3 && !req.proxy.is_active() {
        try_http3_probe(&opened.final_url).await.is_some()
    } else {
        false
    };

    let proto_label = if h3_supported {
        "HTTP/3 (自动协商 · hyper + quinn)".to_string()
    } else {
        format!("{} (自动协商 · hyper)", opened.proto_label)
    };

    Ok(ProbeMeta {
        final_url: opened.final_url,
        total_bytes,
        accept_ranges,
        proto_label,
        h3_supported,
    })
}

/// Execute a real multi-threaded Work-Stealing HTTP/HTTPS download.
pub async fn download_http_task<F>(
    req: HttpDownloadRequest,
    rate_limiter: Arc<RateLimiter>,
    cancel_rx: watch::Receiver<bool>,
    pause_rx: watch::Receiver<bool>,
    on_progress: F,
) -> Result<HttpDownloadOutcome, HttpEngineError>
where
    F: Fn(HttpProgressUpdate) + Send + Sync + 'static,
{
    let meta = probe_url(&req).await?;
    let total_bytes = if meta.total_bytes > 0 {
        meta.total_bytes
    } else {
        req.existing_total_bytes
    };

    // Determine initial segments (resume existing if valid, otherwise split by threads)
    let min_chunk_size: u64 = 512 * 1024;
    let effective_threads = if meta.accept_ranges && total_bytes >= min_chunk_size * 2 {
        let max_by_size = (total_bytes / min_chunk_size).clamp(1, 32) as usize;
        (req.threads as usize).clamp(1, 32).min(max_by_size)
    } else {
        1
    };

    let segments =
        if !req.existing_segments.is_empty() && req.existing_total_bytes == total_bytes && req.part_path.exists() {
            req.existing_segments.clone()
        } else if effective_threads == 1 || total_bytes == 0 {
            vec![SegmentState {
                id: 0,
                start: 0,
                end: if total_bytes > 0 { total_bytes - 1 } else { u64::MAX },
                downloaded: 0,
                done: false,
            }]
        } else {
            let chunk = total_bytes / effective_threads as u64;
            (0..effective_threads)
                .map(|i| {
                    let start = i as u64 * chunk;
                    let end = if i + 1 == effective_threads {
                        total_bytes - 1
                    } else {
                        (i as u64 + 1) * chunk - 1
                    };
                    SegmentState {
                        id: i,
                        start,
                        end,
                        downloaded: 0,
                        done: false,
                    }
                })
                .collect()
        };

    let writer = Arc::new(CoalescedFileWriter::open(
        &req.part_path,
        if total_bytes > 0 { Some(total_bytes) } else { None },
        req.prealloc,
        req.write_cache_mb,
    )?);
    // Seed durable byte intervals from already-persisted resumed segments
    for seg in &segments {
        if seg.downloaded > 0 {
            let dur_end = seg.start.saturating_add(seg.downloaded);
            writer.mark_durable(seg.start, dur_end);
        }
    }

    let pool = Arc::new(Mutex::new(WorkPool::new(segments, total_bytes, effective_threads)));
    let work_notify = Arc::new(Notify::new());
    let active_limit = Arc::new(AtomicUsize::new(effective_threads));
    let fatal_err: Arc<Mutex<Option<HttpEngineError>>> = Arc::new(Mutex::new(None));
    let done_flag = Arc::new(AtomicBool::new(false));
    let bytes_since_tick = Arc::new(AtomicU64::new(0));

    let negotiated_proto = meta.proto_label.clone();
    let piece_size_label = if total_bytes > 0 {
        let per = (total_bytes as f64 / effective_threads as f64) / (1024.0 * 1024.0);
        if per >= 1.0 {
            format!("{per:.1} MB/片")
        } else {
            format!("{:.0} KB/片", per * 1024.0)
        }
    } else {
        "单流传输".to_string()
    };

    // Progress reporting ticker (~250ms)
    let on_progress = Arc::new(on_progress);
    let ticker_handle = {
        let pool = Arc::clone(&pool);
        let writer = Arc::clone(&writer);
        let done_flag = Arc::clone(&done_flag);
        let bytes_since_tick = Arc::clone(&bytes_since_tick);
        let on_progress = Arc::clone(&on_progress);
        let negotiated_proto = negotiated_proto.clone();
        let piece_size_label = piece_size_label.clone();
        tokio::spawn(async move {
            const SPEED_WINDOW: Duration = Duration::from_secs(2);
            const PERIODIC_FLUSH_AGE: Duration = Duration::from_secs(5);
            let mut window_start = Instant::now();
            let mut samples: VecDeque<(Instant, u64)> = VecDeque::with_capacity(16);
            while !done_flag.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(250)).await;
                let _ = writer.flush_if_stale(PERIODIC_FLUSH_AGE).await;
                let _ = writer.sync_if_stale(Duration::from_secs(30)).await;
                let now = Instant::now();
                let delta = bytes_since_tick.swap(0, Ordering::Relaxed);
                samples.push_back((now, delta));
                while let Some(&(ts, _)) = samples.front() {
                    if now.saturating_duration_since(ts) > SPEED_WINDOW {
                        window_start = ts;
                        samples.pop_front();
                    } else {
                        break;
                    }
                }
                let elapsed = now.saturating_duration_since(window_start).as_secs_f64().max(0.2);
                let sum_bytes: u64 = samples.iter().map(|(_, b)| *b).sum();
                let speed_mbps = (sum_bytes as f64 / elapsed) / (1024.0 * 1024.0);

                let mut guard = pool.lock().await;
                guard.sync_atomics();
                let downloaded = guard.total_downloaded();
                let durable_segments = guard.build_durable_segments(&writer);
                let update = HttpProgressUpdate {
                    total_bytes,
                    downloaded_bytes: downloaded,
                    down_speed_mbps: speed_mbps,
                    negotiated_proto: negotiated_proto.clone(),
                    total_pieces: guard.segments.len().max(1) as u32,
                    piece_size_label: piece_size_label.clone(),
                    buckets: guard.build_buckets(),
                    segments: durable_segments,
                    connections: guard.build_connections(),
                };
                drop(guard);
                on_progress(update);
            }
        })
    };

    // Spawn N Work-Stealing workers
    let mut handles = Vec::with_capacity(effective_threads);
    for worker_idx in 0..effective_threads {
        let pool = Arc::clone(&pool);
        let work_notify = Arc::clone(&work_notify);
        let writer = Arc::clone(&writer);
        let rate_limiter = Arc::clone(&rate_limiter);
        let active_limit = Arc::clone(&active_limit);
        let fatal_err = Arc::clone(&fatal_err);
        let bytes_since_tick = Arc::clone(&bytes_since_tick);
        let cancel_rx = cancel_rx.clone();
        let pause_rx = pause_rx.clone();
        let final_url = meta.final_url.clone();
        let proxy = req.proxy.clone();
        let use_auth = req.use_auth;
        let auth_user = req.auth_user.clone();
        let auth_pass = req.auth_pass.clone();
        let accept_ranges = meta.accept_ranges;
        let h3_flag = meta.h3_supported;

        handles.push(tokio::spawn(async move {
            loop {
                if *cancel_rx.borrow() || *pause_rx.borrow() {
                    break;
                }
                if worker_idx >= active_limit.load(Ordering::Relaxed) {
                    break;
                }
                if fatal_err.lock().await.is_some() {
                    break;
                }

                // Register waiter BEFORE releasing `pool` lock to avoid lost wakeups (N-1)
                let notified = work_notify.notified();
                tokio::pin!(notified);
                let (acquired, wait_more) = {
                    let mut guard = pool.lock().await;
                    match guard.acquire_or_steal(worker_idx) {
                        Some(pair) => (Some(pair), false),
                        None if guard.has_in_flight() => {
                            notified.as_mut().enable();
                            (None, true)
                        }
                        None => (None, false),
                    }
                };
                let Some((seg_idx, is_stolen)) = acquired else {
                    if wait_more {
                        let mut c_rx = cancel_rx.clone();
                        let mut p_rx = pause_rx.clone();
                        tokio::select! {
                            _ = &mut notified => {}
                            _ = c_rx.changed() => {}
                            _ = p_rx.changed() => {}
                        }
                        continue;
                    }
                    break;
                };

                let mut retries = 0u8;
                loop {
                    if *cancel_rx.borrow() || *pause_rx.borrow() {
                        break;
                    }
                    let (seg_start, mut cur_off, seg_end, seg_end_atomic, seg_dl_atomic, seg_count) = {
                        let guard = pool.lock().await;
                        let s = &guard.segments[seg_idx];
                        (
                            s.start,
                            s.current_offset(),
                            s.end,
                            Arc::clone(&guard.seg_ends[seg_idx]),
                            Arc::clone(&guard.seg_downloaded[seg_idx]),
                            guard.segments.len(),
                        )
                    };
                    if seg_end != u64::MAX && cur_off > seg_end {
                        let mut guard = pool.lock().await;
                        guard.segments[seg_idx].done = true;
                        guard.assigned[seg_idx] = None;
                        drop(guard);
                        work_notify.notify_waiters();
                        break;
                    }

                    let sent_range = accept_ranges && seg_end != u64::MAX;
                    // For non-Range streams, retries MUST restart from byte 0 to avoid writing shifted data.
                    if !sent_range && cur_off > 0 {
                        cur_off = 0;
                        seg_dl_atomic.store(0, Ordering::Relaxed);
                        let mut guard = pool.lock().await;
                        guard.segments[seg_idx].downloaded = 0;
                    }

                    let mut headers = HeaderMap::new();
                    if use_auth && !auth_user.is_empty() {
                        headers.insert(http::header::AUTHORIZATION, basic_auth_header(&auth_user, &auth_pass));
                    }
                    if sent_range {
                        let range_val = format!("bytes={cur_off}-{seg_end}");
                        if let Ok(hv) = HeaderValue::from_str(&range_val) {
                            headers.insert(http::header::RANGE, hv);
                        }
                    }

                    let mut used_h3 = false;
                    let (status, resp_headers, peer_addr, proto_label, mut body) = if h3_flag && !proxy.is_active() {
                        match send_h3_request_with_slot(&final_url, Method::GET, &headers, worker_idx).await {
                            Ok(h3r) => {
                                used_h3 = true;
                                (
                                    h3r.status,
                                    h3r.headers,
                                    h3r.peer_addr,
                                    "HTTP/3",
                                    ResponseBody::H3(Box::new(h3r.stream)),
                                )
                            }
                            Err(_) => {
                                let opened = match send_hyper_request_with_slot(
                                    &final_url,
                                    Method::GET,
                                    &headers,
                                    &proxy,
                                    worker_idx,
                                )
                                .await
                                {
                                    Ok(o) => o,
                                    Err(e) => {
                                        retries += 1;
                                        if retries >= 4 {
                                            let mut guard = pool.lock().await;
                                            guard.assigned[seg_idx] = None;
                                            drop(guard);
                                            *fatal_err.lock().await = Some(HttpEngineError::Transport(e));
                                            work_notify.notify_waiters();
                                            break;
                                        }
                                        tokio::time::sleep(Duration::from_millis(400 * u64::from(retries))).await;
                                        continue;
                                    }
                                };
                                (
                                    opened.response.status(),
                                    opened.response.headers().clone(),
                                    opened.peer_addr,
                                    opened.proto_label,
                                    ResponseBody::Hyper(opened.response.into_body()),
                                )
                            }
                        }
                    } else {
                        let opened = match send_hyper_request_with_slot(
                            &final_url,
                            Method::GET,
                            &headers,
                            &proxy,
                            worker_idx,
                        )
                        .await
                        {
                            Ok(o) => o,
                            Err(e) => {
                                retries += 1;
                                if retries >= 4 {
                                    let mut guard = pool.lock().await;
                                    guard.assigned[seg_idx] = None;
                                    drop(guard);
                                    *fatal_err.lock().await = Some(HttpEngineError::Transport(e));
                                    work_notify.notify_waiters();
                                    break;
                                }
                                tokio::time::sleep(Duration::from_millis(400 * u64::from(retries))).await;
                                continue;
                            }
                        };
                        (
                            opened.response.status(),
                            opened.response.headers().clone(),
                            opened.peer_addr,
                            opened.proto_label,
                            ResponseBody::Hyper(opened.response.into_body()),
                        )
                    };

                    // Automatic concurrency downgrade on 429 / 503
                    if status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE {
                        let prev = active_limit.load(Ordering::Relaxed);
                        if prev > 1 {
                            active_limit.store((prev / 2).max(1), Ordering::Relaxed);
                        }
                        if worker_idx >= active_limit.load(Ordering::Relaxed) {
                            let mut guard = pool.lock().await;
                            guard.assigned[seg_idx] = None;
                            drop(guard);
                            work_notify.notify_waiters();
                            break;
                        }
                        retries += 1;
                        if retries >= 5 {
                            let mut guard = pool.lock().await;
                            guard.assigned[seg_idx] = None;
                            drop(guard);
                            *fatal_err.lock().await = Some(HttpEngineError::HttpStatus(status.as_u16()));
                            work_notify.notify_waiters();
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(800 * u64::from(retries))).await;
                        continue;
                    }

                    // Strict Range response validation (L-02)
                    if sent_range {
                        if status == StatusCode::PARTIAL_CONTENT {
                            let cr_raw = resp_headers
                                .get(http::header::CONTENT_RANGE)
                                .and_then(|v| v.to_str().ok());
                            match cr_raw.and_then(parse_content_range) {
                                Some((cr_start, cr_end, cr_total))
                                    if cr_start == cur_off
                                        && cr_end >= cur_off
                                        && (total_bytes == 0
                                            || cr_total.is_none()
                                            || cr_total == Some(total_bytes)) => {}
                                other => {
                                    let mut guard = pool.lock().await;
                                    guard.assigned[seg_idx] = None;
                                    drop(guard);
                                    *fatal_err.lock().await = Some(HttpEngineError::RangeMismatch(format!(
                                        "expected start={cur_off}, total={total_bytes}, got {other:?}"
                                    )));
                                    work_notify.notify_waiters();
                                    break;
                                }
                            }
                        } else if status == StatusCode::OK && cur_off == 0 && seg_count == 1 {
                            // Single-segment request starting at 0: 200 OK is safe.
                        } else if status == StatusCode::OK {
                            let mut guard = pool.lock().await;
                            guard.assigned[seg_idx] = None;
                            drop(guard);
                            *fatal_err.lock().await = Some(HttpEngineError::RangeMismatch(format!(
                                "server ignored Range header (returned 200 OK for bytes={cur_off}-{seg_end})"
                            )));
                            work_notify.notify_waiters();
                            break;
                        } else {
                            *fatal_err.lock().await = Some(HttpEngineError::HttpStatus(status.as_u16()));
                            work_notify.notify_waiters();
                            break;
                        }
                    } else if status == StatusCode::PARTIAL_CONTENT {
                        let cr_ok = resp_headers
                            .get(http::header::CONTENT_RANGE)
                            .and_then(|v| v.to_str().ok())
                            .and_then(parse_content_range)
                            .is_some_and(|(s, _, _)| s == cur_off);
                        if !cr_ok {
                            *fatal_err.lock().await = Some(HttpEngineError::RangeMismatch(
                                "unexpected 206 Content-Range on non-Range request".to_string(),
                            ));
                            work_notify.notify_waiters();
                            break;
                        }
                    } else if !status.is_success() {
                        *fatal_err.lock().await = Some(HttpEngineError::HttpStatus(status.as_u16()));
                        work_notify.notify_waiters();
                        break;
                    }

                    {
                        let mut guard = pool.lock().await;
                        let w = &mut guard.workers[worker_idx];
                        w.addr = peer_addr;
                        w.proto = if used_h3 {
                            "HTTP/3".to_string()
                        } else {
                            proto_label.to_string()
                        };
                        w.start = cur_off;
                        w.end = seg_end;
                        w.stolen = is_stolen;
                        w.active = true;
                    }

                    const LOCAL_BATCH_BYTES: usize = 512 * 1024;
                    const LOCAL_BATCH_MAX_AGE: Duration = Duration::from_millis(150);
                    const IDLE_READ_TIMEOUT: Duration = Duration::from_secs(10);
                    let mut write_offset = cur_off;
                    let mut batch_offset = cur_off;
                    let mut batch_buf = BytesMut::with_capacity(LOCAL_BATCH_BYTES);
                    let mut batch_start = Instant::now();
                    let mut win_bytes = 0u64;
                    let mut win_start = Instant::now();
                    let mut stream_err = false;

                    loop {
                        if *cancel_rx.borrow() || *pause_rx.borrow() {
                            break;
                        }
                        let mut data = match tokio::time::timeout(IDLE_READ_TIMEOUT, body.next_chunk()).await {
                            Ok(Ok(Some(d))) => d,
                            Ok(Ok(None)) => break,
                            Ok(Err(())) | Err(_) => {
                                stream_err = true;
                                break;
                            }
                        };

                        // Lock-free check of dynamically updated `seg.end` in case another worker stole our tail
                        let cur_end = seg_end_atomic.load(Ordering::Acquire);
                        if cur_end != u64::MAX {
                            if write_offset > cur_end {
                                break;
                            }
                            let max_keep = (cur_end - write_offset + 1) as usize;
                            if data.len() > max_keep {
                                data = data.slice(0..max_keep);
                            }
                        }

                        let len = data.len();
                        let wait = rate_limiter.reserve(len);
                        if !wait.is_zero() {
                            let mut c_rx = cancel_rx.clone();
                            let mut p_rx = pause_rx.clone();
                            tokio::select! {
                                _ = tokio::time::sleep(wait) => {}
                                _ = c_rx.changed() => break,
                                _ = p_rx.changed() => break,
                            }
                        }

                        if batch_buf.is_empty() {
                            batch_offset = write_offset;
                            batch_start = Instant::now();
                        }
                        batch_buf.extend_from_slice(&data);
                        write_offset += len as u64;
                        win_bytes += len as u64;
                        bytes_since_tick.fetch_add(len as u64, Ordering::Relaxed);
                        let clamped_end = if cur_end == u64::MAX {
                            write_offset
                        } else {
                            write_offset.min(cur_end.saturating_add(1))
                        };
                        seg_dl_atomic.store(clamped_end.saturating_sub(seg_start), Ordering::Relaxed);

                        let should_flush = batch_buf.len() >= LOCAL_BATCH_BYTES
                            || batch_start.elapsed() >= LOCAL_BATCH_MAX_AGE
                            || (cur_end != u64::MAX && write_offset > cur_end);
                        if should_flush {
                            let chunk = batch_buf.split().freeze();
                            if let Err(io_err) = writer.write_at(batch_offset, chunk).await {
                                *fatal_err.lock().await = Some(HttpEngineError::Io(io_err));
                                stream_err = true;
                                break;
                            }
                        }

                        let dt = win_start.elapsed().as_secs_f64();
                        if dt >= 1.0 {
                            let speed_bps = (win_bytes as f64 / dt) as u64;
                            let mut guard = pool.lock().await;
                            guard.workers[worker_idx].speed_bps = speed_bps;
                            guard.workers[worker_idx].end = cur_end;
                            win_bytes = 0;
                            win_start = Instant::now();
                        }
                        if cur_end != u64::MAX && write_offset > cur_end {
                            break;
                        }
                    }

                    if !batch_buf.is_empty() {
                        let chunk = batch_buf.split().freeze();
                        if let Err(io_err) = writer.write_at(batch_offset, chunk).await {
                            *fatal_err.lock().await = Some(HttpEngineError::Io(io_err));
                            stream_err = true;
                        }
                    }

                    if *cancel_rx.borrow() || *pause_rx.borrow() {
                        let mut guard = pool.lock().await;
                        guard.assigned[seg_idx] = None;
                        guard.workers[worker_idx].active = false;
                        drop(guard);
                        work_notify.notify_waiters();
                        break;
                    }

                    // Detect premature EOF when bounded segment has not reached its end byte (L-03)
                    let final_seg_end = seg_end_atomic.load(Ordering::Acquire);
                    if !stream_err
                        && ((final_seg_end != u64::MAX && write_offset <= final_seg_end)
                            || (final_seg_end == u64::MAX && total_bytes > 0 && write_offset < total_bytes))
                    {
                        stream_err = true;
                    }

                    if stream_err {
                        retries += 1;
                        if retries >= 4 || fatal_err.lock().await.is_some() {
                            let mut guard = pool.lock().await;
                            guard.assigned[seg_idx] = None;
                            guard.workers[worker_idx].active = false;
                            drop(guard);
                            work_notify.notify_waiters();
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(500 * u64::from(retries))).await;
                        continue;
                    }

                    // Segment finished cleanly
                    {
                        let mut guard = pool.lock().await;
                        if final_seg_end != u64::MAX {
                            let exact_len = final_seg_end.saturating_sub(seg_start).saturating_add(1);
                            seg_dl_atomic.store(exact_len, Ordering::Relaxed);
                            guard.segments[seg_idx].downloaded = exact_len;
                        }
                        guard.segments[seg_idx].done = true;
                        guard.assigned[seg_idx] = None;
                        guard.workers[worker_idx].active = false;
                        guard.workers[worker_idx].speed_bps = 0;
                    }
                    work_notify.notify_waiters();
                    break;
                }
            }
        }));
    }

    for h in handles {
        let _ = h.await;
    }
    done_flag.store(true, Ordering::Relaxed);
    let _ = ticker_handle.await;

    // Flush before emitting final snapshot so persisted durable_segments include all written bytes (L-01)
    let flush_res = writer.flush().await;
    if *pause_rx.borrow() && flush_res.is_ok() {
        let _ = writer.sync_data().await;
    }

    // Emit final snapshot before checking pause/cancel/finalize
    {
        let mut guard = pool.lock().await;
        guard.sync_atomics();
        let durable_segments = guard.build_durable_segments(&writer);
        on_progress(HttpProgressUpdate {
            total_bytes,
            downloaded_bytes: guard.total_downloaded(),
            down_speed_mbps: 0.0,
            negotiated_proto: negotiated_proto.clone(),
            total_pieces: guard.segments.len().max(1) as u32,
            piece_size_label,
            buckets: guard.build_buckets(),
            segments: durable_segments,
            connections: Vec::new(),
        });
    }

    if *cancel_rx.borrow() {
        return Err(HttpEngineError::Cancelled);
    }
    if *pause_rx.borrow() {
        return Err(HttpEngineError::Paused);
    }
    if let Some(err) = fatal_err.lock().await.take() {
        return Err(err);
    }
    if let Err(io_err) = flush_res {
        return Err(HttpEngineError::Io(io_err));
    }

    // Completeness verification before finalize (L-03)
    {
        let mut guard = pool.lock().await;
        guard.sync_atomics();
        let all_done = guard.segments.iter().all(|s| s.done);
        let downloaded = guard.total_downloaded();
        let bytes_ok = total_bytes == 0 || downloaded == total_bytes;
        if !all_done || !bytes_ok {
            return Err(HttpEngineError::Incomplete {
                downloaded,
                total: total_bytes,
            });
        }
    }

    // Extract Arc<CoalescedFileWriter> cleanly and finalize (.part -> final)
    let owned_writer =
        Arc::try_unwrap(writer).map_err(|_| HttpEngineError::Io(std::io::Error::other("writer still referenced")))?;
    owned_writer.finalize(&req.final_path).await?;
    let final_total = if total_bytes > 0 {
        total_bytes
    } else {
        std::fs::metadata(&req.final_path).map(|m| m.len()).unwrap_or(0)
    };

    Ok(HttpDownloadOutcome {
        total_bytes: final_total,
        negotiated_proto,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use windm_core::ProxyMode;

    #[tokio::test]
    async fn work_stealing_multi_range_http_download_end_to_end() {
        // 3 MB deterministic payload
        let payload: Vec<u8> = (0..(3 * 1024 * 1024)).map(|i| ((i * 31) % 251) as u8).collect();
        let payload_arc = Arc::new(payload);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server_payload = Arc::clone(&payload_arc);
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let data = Arc::clone(&server_payload);
                tokio::spawn(async move {
                    let mut req_buf = vec![0u8; 4096];
                    let Ok(n) = sock.read(&mut req_buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req_str = String::from_utf8_lossy(&req_buf[..n]);
                    let first_line = req_str.lines().next().unwrap_or("");
                    let is_head = first_line.starts_with("HEAD ");
                    let range_hdr = req_str
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                        .and_then(|l| l.split_once(':'))
                        .map(|(_, v)| v.trim().to_string());

                    if is_head {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else if let Some(r) = range_hdr.and_then(|v| v.strip_prefix("bytes=").map(ToString::to_string))
                        && let Some((s, e)) = r.split_once('-')
                        && let (Ok(start), Ok(end)) = (s.parse::<usize>(), e.parse::<usize>())
                    {
                        let end_clamped = end.min(data.len() - 1);
                        let slice = &data[start..=end_clamped];
                        let hdr = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            slice.len(),
                            start,
                            end_clamped,
                            data.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes()).await;
                        let _ = sock.write_all(slice).await;
                    } else {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            data.len()
                        );
                        let _ = sock.write_all(hdr.as_bytes()).await;
                        let _ = sock.write_all(&data).await;
                    }
                });
            }
        });

        let dir = std::env::temp_dir().join("windm_http_e2e");
        let _ = std::fs::create_dir_all(&dir);
        let final_path = dir.join("test_3mb.bin");
        let part_path = dir.join("test_3mb.bin.part");
        let _ = std::fs::remove_file(&final_path);
        let _ = std::fs::remove_file(&part_path);

        let req = HttpDownloadRequest {
            task_id: "e2e_1".into(),
            url: format!("http://{addr}/test_3mb.bin"),
            final_path: final_path.clone(),
            part_path: part_path.clone(),
            threads: 4,
            prealloc: PreallocMode::Sparse,
            write_cache_mb: 16,
            use_auth: false,
            auth_user: String::new(),
            auth_pass: String::new(),
            proxy: ProxyConfig::from_settings(ProxyMode::None, "", "", "", ""),
            existing_segments: Vec::new(),
            existing_total_bytes: 0,
        };

        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let (_pause_tx, pause_rx) = watch::channel(false);
        let outcome = download_http_task(req, Arc::new(RateLimiter::new(0)), cancel_rx, pause_rx, |_upd| {})
            .await
            .unwrap();

        server.abort();
        assert_eq!(outcome.total_bytes, payload_arc.len() as u64);
        let written = std::fs::read(&final_path).unwrap();
        assert_eq!(written, *payload_arc);
        let _ = std::fs::remove_file(&final_path);
    }

    #[test]
    fn parse_content_range_validates_strictly() {
        assert_eq!(parse_content_range("bytes 0-99/1000"), Some((0, 99, Some(1000))));
        assert_eq!(parse_content_range("bytes 500-999/*"), Some((500, 999, None)));
        assert_eq!(parse_content_range("bytes 100-50/1000"), None);
        assert_eq!(parse_content_range("items 0-10/100"), None);
        assert_eq!(parse_content_range("bytes */1000"), None);
    }
}
