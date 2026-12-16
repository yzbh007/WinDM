use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use suppaftp::tokio::{AsyncRustlsConnector, AsyncRustlsFtpStream};
use suppaftp::types::FileType;
use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::sync::watch;
use url::Url;
use windm_core::{BucketState, ConnectionInfo, PreallocMode, RateLimiter, format_speed_mbps};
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
}

#[derive(Debug, Clone)]
pub struct FtpProgressUpdate {
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub down_speed_mbps: f64,
    pub negotiated_proto: String,
    pub buckets: Vec<BucketState>,
    pub connections: Vec<ConnectionInfo>,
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
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("valid TLS versions")
    .with_root_certificates(root_store)
    .with_no_client_auth();
    Arc::new(cfg)
}

/// Execute a real FTP/FTPS download via `suppaftp` (passive mode, binary `TYPE I`, `REST` resume).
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
    let parsed = Url::parse(&req.url).map_err(|e| FtpEngineError::InvalidUrl(e.to_string()))?;
    let is_ftps = parsed.scheme().eq_ignore_ascii_case("ftps");
    let host = parsed
        .host_str()
        .ok_or_else(|| FtpEngineError::InvalidUrl("Missing host".into()))?
        .to_string();
    let port = parsed.port().unwrap_or(21);
    let remote_path = parsed.path().to_string();
    if remote_path.is_empty() || remote_path == "/" {
        return Err(FtpEngineError::InvalidUrl("FTP path does not specify a file".into()));
    }

    let addr = format!("{host}:{port}");
    let mut ftp = AsyncRustlsFtpStream::connect(&addr)
        .await
        .map_err(|e| FtpEngineError::Ftp(format!("Connection failed ({addr}): {e}")))?;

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

    let (user, pass) = if req.use_auth && !req.auth_user.is_empty() {
        (req.auth_user.as_str(), req.auth_pass.as_str())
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

    let total_bytes = ftp.size(&remote_path).await.unwrap_or(0) as u64;

    let mut offset = if req.resume_offset > 0 && req.part_path.exists() {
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
            let _ = ftp.quit().await;
            return Err(FtpEngineError::Paused);
        }

        let n = data_stream
            .read(&mut buf)
            .await
            .map_err(|e| FtpEngineError::Ftp(format!("Data stream read error: {e}")))?;
        if n == 0 {
            break;
        }

        let wait = rate_limiter.reserve(n);
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }

        let chunk = Bytes::copy_from_slice(&buf[..n]);
        writer.write_at(offset, chunk).await?;
        offset += n as u64;
        win_bytes += n as u64;

        let dt = win_start.elapsed().as_secs_f64();
        if dt >= 0.25 {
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

            on_progress(FtpProgressUpdate {
                total_bytes,
                downloaded_bytes: offset,
                down_speed_mbps: speed_mbps,
                negotiated_proto: negotiated_proto.clone(),
                buckets,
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

    let final_total = if total_bytes > 0 { total_bytes } else { offset };
    on_progress(FtpProgressUpdate {
        total_bytes: final_total,
        downloaded_bytes: offset,
        down_speed_mbps: 0.0,
        negotiated_proto: negotiated_proto.clone(),
        buckets: vec![BucketState::Done; 8],
        connections: Vec::new(),
    });

    let _ = tokio::time::timeout(Duration::from_secs(2), data_stream.finish()).await;
    let _ = tokio::time::timeout(Duration::from_secs(2), ftp.quit()).await;

    writer.finalize(&req.final_path).await?;

    Ok(FtpDownloadOutcome {
        total_bytes: final_total,
        negotiated_proto,
    })
}
