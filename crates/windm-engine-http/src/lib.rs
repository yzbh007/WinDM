pub mod downloader;
pub mod transport;

pub use downloader::{
    HttpDownloadOutcome, HttpDownloadRequest, HttpEngineError, HttpProgressUpdate, download_http_task,
};
pub use transport::{
    ProxyConfig, UrlProbeInfo, download_http_to_file_with_progress, fetch_http_bytes, fetch_http_bytes_with_headers,
    probe_http_url, test_proxy_connectivity,
};
